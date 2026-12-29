import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import { afterEach, describe, expect, it, vi } from "vitest";
import { api, ApiCallError } from "../../services/ipc";
import { SkillsPage } from "./SkillsPage";

function renderPage() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: 0 } },
  });
  return render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <SkillsPage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

afterEach(() => {
  vi.restoreAllMocks();
});

describe("SkillsPage", () => {
  it("shows an empty state when no Skills exist", async () => {
    vi.spyOn(api.settings, "get").mockResolvedValue({
      theme: "dark",
      language: "zh-CN",
      workspace: null,
      customAgentPaths: {},
      scanOnStartup: true,
      networkTimeoutSecs: 45,
      mcpTestTimeoutSecs: 20,
      confirmBeforeInstall: true,
    });
    vi.spyOn(api.skills, "list").mockResolvedValue([]);
    renderPage();
    expect(await screen.findByText(/还没有发现技能/)).toBeInTheDocument();
  });

  it("shows the backend error instead of inventing data", async () => {
    vi.spyOn(api.settings, "get").mockResolvedValue({
      theme: "dark",
      language: "zh-CN",
      workspace: null,
      customAgentPaths: {},
      scanOnStartup: true,
      networkTimeoutSecs: 45,
      mcpTestTimeoutSecs: 20,
      confirmBeforeInstall: true,
    });
    vi.spyOn(api.skills, "list").mockRejectedValue(new ApiCallError("permission_denied", "skills root is not readable"));
    renderPage();
    expect(await screen.findByText(/skills root is not readable/)).toBeInTheDocument();
  });

  it("opens the Skill import dialog and inspects a local candidate", async () => {
    const user = userEvent.setup();
    vi.spyOn(api.settings, "get").mockResolvedValue({
      theme: "dark",
      language: "zh-CN",
      workspace: null,
      customAgentPaths: {},
      scanOnStartup: true,
      networkTimeoutSecs: 45,
      mcpTestTimeoutSecs: 20,
      confirmBeforeInstall: true,
    });
    vi.spyOn(api.skills, "list").mockResolvedValue([]);
    const inspect = vi.spyOn(api.skills, "inspectSource").mockResolvedValue({
      inspectionId: "inspection-1",
      sourceKind: "local",
      sourceDisplay: "D:\\demo",
      candidates: [
        {
          id: "demo-skill",
          name: "demo-skill",
          description: "A harmless demo skill",
          versionLabel: "1.0.0",
          relativePath: "demo-skill",
          contentHash: "a".repeat(64),
          fileCount: 2,
          sizeBytes: 128,
          valid: true,
          warnings: [],
        },
      ],
      warnings: [],
    });

    renderPage();
    await user.click(await screen.findByRole("button", { name: "安装技能" }));
    expect(await screen.findByRole("heading", { name: "安装技能" })).toBeInTheDocument();
    await user.type(screen.getByLabelText("本地目录"), "D:\\demo");
    await user.click(screen.getByRole("button", { name: "检查来源" }));

    await waitFor(() => {
      expect(inspect).toHaveBeenCalledWith({ kind: "local", path: "D:\\demo" });
    });
    expect(await screen.findByText("demo-skill")).toBeInTheDocument();
    expect(screen.getByText("A harmless demo skill")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "生成安装计划" })).toBeEnabled();
    await user.type(screen.getByLabelText("本地目录"), "-other");
    expect(screen.getByRole("button", { name: "生成安装计划" })).toBeDisabled();
    expect(screen.queryByText("demo-skill")).toBeNull();
    const picker = vi.spyOn(api, "pickPath").mockResolvedValue("D:\\new folder");
    await user.click(screen.getByRole("button", { name: "选择本地目录" }));
    expect(picker).toHaveBeenCalledWith("folder");
    expect(screen.getByLabelText("本地目录")).toHaveValue("D:\\new folder");
    expect(inspect).toHaveBeenCalledOnce();
  });
});
