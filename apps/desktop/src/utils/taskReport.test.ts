import { describe, expect, it } from "vitest";
import i18n from "../i18n";
import type { TaskRunState } from "../types/api";
import { buildTaskRunMarkdown, codeFence, taskReportFilename } from "./taskReport";

const run: TaskRunState = {
  id: "taskrun-abc",
  revision: 2,
  timeoutSecs: 600,
  goal: "Ship feature\nwith care",
  workspace: "D:\\work",
  permissionMode: "workspaceWrite",
  status: "failed",
  createdAt: "2026-12-01T10:00:00Z",
  finishedAt: "2026-12-01T10:02:00Z",
  tasks: [
    {
      id: "t1",
      title: "Review changes",
      domain: "review",
      agentId: "claude-code",
      agentName: "Claude Code",
      status: "failed",
      output: "line1\n```js\nconsole.log(1)\n```\n",
      outputTruncated: true,
      error: "CLI exited with code 2",
      exitCode: 2,
      durationMs: 1_500,
    },
    {
      id: "t2",
      title: "Test changes",
      domain: "testing",
      agentId: "codex",
      agentName: "OpenAI Codex",
      status: "completed",
      output: "",
      outputTruncated: false,
      exitCode: 0,
    },
  ],
};

describe("task run report", () => {
  it("exports status, metadata, outputs, and truncation notes as Markdown", () => {
    const markdown = buildTaskRunMarkdown(run, i18n.getFixedT("en"));
    expect(markdown).toContain("# AgentDock task report");
    expect(markdown).toContain("- Run ID: `taskrun-abc`");
    expect(markdown).toContain("- Overall goal: Ship feature with care");
    expect(markdown).toContain("- Workspace: `D:\\work`");
    expect(markdown).toContain("- Permission mode: Workspace write");
    expect(markdown).toContain("- Status: Completed with failures");
    expect(markdown).toContain("- Time limit per task: 10 min");
    expect(markdown).toContain("Finished 2026-12-01T10:02:00Z");
    expect(markdown).toContain("## Review changes");
    expect(markdown).toContain("- Domain: Code review");
    expect(markdown).toContain("- Status: Failed");
    expect(markdown).toContain("- Exit code: 2");
    expect(markdown).toContain("- Duration: 1500 ms");
    expect(markdown).toContain("- Error: CLI exited with code 2");
    expect(markdown).toContain("````text\nline1\n```js\nconsole.log(1)\n```\n````");
    expect(markdown).toContain("Oversized lines or output beyond 120,000 characters were omitted.");
    expect(markdown).toContain("## Test changes");
    expect(markdown).toContain("No output yet");
  });

  it("chooses a fence that cannot be closed by the output", () => {
    expect(codeFence("plain")).toBe("```");
    expect(codeFence("has ``` and ````")).toBe("`````");
  });

  it("uses a safe filename", () => {
    expect(taskReportFilename({ ...run, id: "taskrun/a b" })).toBe("agentdock-task-run-taskrun-a-b.md");
  });
});
