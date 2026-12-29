import type { TFunction } from "i18next";
import type { TaskRunState } from "../types/api";

function oneLine(value: string): string {
  return value.replace(/\s+/g, " ").trim();
}

function inline(value: string): string {
  return oneLine(value).replace(/`/g, "\\`");
}

/** Fence with one more backtick than the longest run in the output. */
export function codeFence(value: string): string {
  const runs = value.match(/`+/g) ?? [];
  const longest = runs.reduce((length, run) => Math.max(length, run.length), 0);
  return "`".repeat(Math.max(3, longest + 1));
}

export function taskReportFilename(run: TaskRunState): string {
  const safeId = run.id.replace(/[^A-Za-z0-9._-]+/g, "-");
  return `agentdock-task-run-${safeId}.md`;
}

export function buildTaskRunMarkdown(run: TaskRunState, t: TFunction): string {
  const lines: string[] = [
    `# ${t("tasks.reportTitle")}`,
    "",
    `- ${t("tasks.runId")}: \`${inline(run.id)}\``,
    `- ${t("tasks.goalLabel")}: ${inline(run.goal)}`,
    `- ${t("tasks.workspaceLabel")}: \`${inline(run.workspace)}\``,
    `- ${t("tasks.permissionLabel")}: ${t(
      run.permissionMode === "readOnly" ? "tasks.permissionReadOnly" : "tasks.permissionWorkspaceWrite",
    )}`,
    `- ${t("tasks.statusLabel")}: ${t(`tasks.runStatus.${run.status}`)}`,
    `- ${t("tasks.created", { date: run.createdAt })}`,
  ];
  if (run.finishedAt) lines.push(`- ${t("tasks.finished", { date: run.finishedAt })}`);
  if (run.timeoutSecs) {
    lines.push(`- ${t("tasks.timeLimit")}: ${t("tasks.minutes", { count: Math.max(1, Math.round(run.timeoutSecs / 60)) })}`);
  }
  for (const task of run.tasks) {
    lines.push(
      "",
      `## ${inline(task.title)}`,
      "",
      `- ${t("tasks.agentLabel")}: ${inline(task.agentName)}`,
      `- ${t("tasks.domainLabel")}: ${t(`tasks.domains.${task.domain}`, { defaultValue: task.domain })}`,
      `- ${t("tasks.statusLabel")}: ${t(`tasks.taskStatus.${task.status}`)}`,
    );
    if (task.exitCode != null) lines.push(`- ${t("tasks.exitCode")}: ${task.exitCode}`);
    if (task.durationMs != null) lines.push(`- ${t("tasks.duration")}: ${task.durationMs} ms`);
    if (task.error) lines.push(`- ${t("tasks.error")}: ${inline(task.error)}`);
    const output = (task.output || t("tasks.noOutput")).replace(/\r\n/g, "\n").replace(/\n+$/, "");
    const fence = codeFence(output);
    lines.push("", `### ${t("tasks.output")}`, "", `${fence}text`, output, fence);
    if (task.outputTruncated) lines.push("", `> ${t("tasks.outputTruncated")}`);
  }
  return `${lines.join("\n")}\n`;
}
