import type { TaskAgentInfo } from "../types/api";

export type TaskDomain = "coding" | "frontend" | "review" | "testing" | "docs" | "refactor" | "research" | "debug";

export const TASK_DOMAINS: TaskDomain[] = [
  "coding",
  "frontend",
  "review",
  "testing",
  "docs",
  "refactor",
  "research",
  "debug",
];

export const TASK_DOMAIN_PREFERENCES: Record<TaskDomain, string[]> = {
  coding: ["codex", "cursor", "claude-code", "opencode", "gemini-cli"],
  frontend: ["cursor", "claude-code", "codex", "opencode", "gemini-cli"],
  review: ["claude-code", "codex", "gemini-cli", "cursor", "opencode"],
  testing: ["codex", "claude-code", "opencode", "cursor", "gemini-cli"],
  docs: ["claude-code", "gemini-cli", "codex", "cursor", "opencode"],
  refactor: ["cursor", "claude-code", "codex", "opencode", "gemini-cli"],
  research: ["gemini-cli", "claude-code", "codex", "opencode", "cursor"],
  debug: ["codex", "claude-code", "opencode", "cursor", "gemini-cli"],
};

export function preferredAgentId(domain: TaskDomain, available: TaskAgentInfo[]): string {
  for (const candidate of TASK_DOMAIN_PREFERENCES[domain]) {
    if (available.some((agent) => agent.agentId === candidate)) {
      return candidate;
    }
  }
  return available[0]?.agentId ?? "";
}
