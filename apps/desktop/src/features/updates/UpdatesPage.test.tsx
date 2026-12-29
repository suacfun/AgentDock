import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import { afterEach, describe, expect, it, vi } from "vitest";
import { api } from "../../services/ipc";
import type { CopyReport } from "../../types/api";
import { UpdatePolicy, UpdatesPage } from "./UpdatesPage";

describe("UpdatePolicy", () => {
  it("explains that automatic updates are unavailable and exposes no fake action buttons", () => {
    render(<UpdatePolicy />);
    expect(screen.getByRole("heading", { name: "更新" })).toBeInTheDocument();
    expect(screen.getByText(/不执行自动更新/)).toBeInTheDocument();
    expect(screen.queryByRole("button")).not.toBeInTheDocument();
  });
});

const report: CopyReport = {
  checkedAt: "2026-12-01T00:00:00Z",
  candidate: null,
  copies: [{
    id: "known", name: "demo-skill", agentId: "codex", scope: "global", version: "1.2.3",
    target: "D:\\test\\demo-skill", status: "modified", libraryStatus: "matches",
    installedAt: null, recordedHash: "a".repeat(64), currentHash: "b".repeat(64),
    localChanges: { added: 1, removed: 0, changed: 0, files: [{ path: "中文 说明.txt", kind: "added" }] },
    candidateChanges: null,
  }],
};

function setup() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  vi.spyOn(api.settings, "get").mockResolvedValue({
    theme: "dark", language: "zh-CN", workspace: null, customAgentPaths: {},
    scanOnStartup: true, networkTimeoutSecs: 45, mcpTestTimeoutSecs: 20, confirmBeforeInstall: true,
  });
  const check = vi.spyOn(api.skills, "checkCopies").mockResolvedValue(report);
  const pick = vi.spyOn(api, "pickPath").mockResolvedValue(null);
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter><UpdatesPage /></MemoryRouter>
    </QueryClientProvider>,
  );
  return { check, pick, user: userEvent.setup() };
}

afterEach(() => { vi.restoreAllMocks(); });

describe("local copy checks", () => {
  it("scans only on request and shows verified file differences", async () => {
    const { user, check } = setup();
    expect(check).not.toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "检查副本" }));
    expect(check).toHaveBeenCalledWith(null);
    expect(await screen.findByText("有改动")).toBeVisible();
    await user.click(screen.getByRole("button", { name: /详情 demo-skill codex/ }));
    expect(screen.getByText("中文 说明.txt")).toBeVisible();
    await user.type(screen.getByRole("searchbox"), "no-such-skill");
    expect(screen.getByText("没有符合筛选条件的结果。")).toBeVisible();
  });

  it("selects an optional directory, preserves it on cancellation and hides stale reports", async () => {
    const { user, check, pick } = setup();
    const folder = "D:\\工作 区\\demo-skill";
    pick.mockResolvedValueOnce(folder);
    const browse = screen.getByRole("button", { name: "选择本地候选目录" });
    await user.click(browse);
    expect(pick).toHaveBeenCalledWith("folder");
    await user.click(browse);
    expect(screen.getByLabelText("本地候选目录")).toHaveValue(folder);
    expect(check).not.toHaveBeenCalled();
    check.mockResolvedValue({
      ...report, candidate: { name: "demo-skill", version: null, contentHash: "c".repeat(64) },
      copies: [{ ...report.copies[0], candidateChanges: { added: 0, removed: 0, changed: 1, files: [{ kind: "changed", path: "SKILL.md" }] } }],
    });
    await user.click(screen.getByRole("button", { name: "对比目录" }));
    expect(check).toHaveBeenCalledWith(folder);
    expect(await screen.findByText("有差异")).toBeVisible();
    await user.click(screen.getByRole("button", { name: /详情 demo-skill/ }));
    expect(screen.getByText("SKILL.md")).toBeVisible();
    await user.click(screen.getByRole("button", { name: "清空目录" }));
    expect(screen.queryByText("有差异")).toBeNull();
    expect(screen.getByRole("button", { name: "检查副本" })).toBeEnabled();
  });

  it("does not report a clean result for errors or an empty scope", async () => {
    const { user, check } = setup();
    check.mockRejectedValueOnce(new Error("folder permission denied"));
    await user.click(screen.getByRole("button", { name: "检查副本" }));
    expect(await screen.findByText(/folder permission denied/)).toBeVisible();
    check.mockResolvedValue({ ...report, copies: [] });
    await user.click(screen.getByRole("button", { name: "检查副本" }));
    expect(await screen.findByText(/此范围内没有托管技能/)).toBeVisible();
    expect(screen.queryByText(/哈希均与安装记录一致/)).toBeNull();
  });
});
