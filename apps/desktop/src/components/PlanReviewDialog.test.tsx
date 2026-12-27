import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { OperationPlan } from "../types/api";
import { PlanReviewDialog } from "./ui";

const basePlan: OperationPlan = {
  id: "plan-1",
  kind: "skillInstall",
  summary: "Install 'demo' for 1 agent (global)",
  agentIds: ["codex"],
  createdAt: new Date().toISOString(),
  expiresAt: new Date(Date.now() + 600_000).toISOString(),
  changes: [
    {
      path: "D:\\home\\.agents\\skills\\demo\\SKILL.md",
      action: "create",
      summary: "Create file",
      diff: "--- a\n+++ b\n+hello",
      sensitive: false,
      size: 5,
    },
  ],
  warnings: [],
  metadata: {},
};

describe("PlanReviewDialog", () => {
  it("shows the diff, target agent, and confirm button", () => {
    render(
      <PlanReviewDialog
        open
        plans={[basePlan]}
        busy={false}
        onCancel={() => undefined}
        onConfirm={() => undefined}
      />,
    );
    expect(screen.getByRole("heading", { name: "确认文件变更" })).toBeInTheDocument();
    expect(screen.getByText("安装“demo”到 1 个智能体（全局）")).toBeInTheDocument();
    expect(screen.getByText(/\+hello/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "应用并创建备份" })).toBeEnabled();
  });

  it("disables apply when a critical security finding blocks the plan", () => {
    const blocked: OperationPlan = {
      ...basePlan,
      securityReport: {
        target: "demo",
        scannedAt: new Date().toISOString(),
        rulesVersion: "2026.12.1",
        findings: [],
        filesScanned: 1,
        bytesScanned: 10,
        skippedFiles: 0,
        limitations: [],
        blocked: true,
      },
    };
    render(
      <PlanReviewDialog
        open
        plans={[blocked]}
        busy={false}
        onCancel={() => undefined}
        onConfirm={vi.fn()}
      />,
    );
    expect(screen.getByRole("button", { name: "应用并创建备份" })).toBeDisabled();
    expect(screen.getByText("存在阻止安装的严重发现。")).toBeInTheDocument();
  });
});
