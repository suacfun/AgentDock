import type { TFunction } from "i18next";

const SCOPES = new Set(["global", "project", "local"]);
const CONFIG_KIND_KEYS: Record<string, string> = {
  mcp: "configurations.kindLabels.mcp",
  settings: "configurations.kindLabels.settings",
  configHome: "configurations.kindLabels.configHome",
};
const SOURCE_KINDS = new Set(["local", "zip", "github", "discovered", "unknown"]);

const CONFIG_NOTE_KEYS: Record<string, string> = {
  "Official user skills root; Cursor also reads this shared directory": "backend.configNotes.officialUserSkillsRoot",
  "Repository .agents/skills root": "backend.configNotes.repositoryAgentsSkillsRoot",
  "User config; contains [mcp_servers.*] and [[skills.config]]": "backend.configNotes.userConfig",
  "Loaded by Codex only after the project is trusted": "backend.configNotes.projectTrusted",
  "Personal skills directory": "backend.configNotes.personalSkillsDirectory",
  "Root project skills directory; nested .claude/skills require a workspace scan": "backend.configNotes.projectRootSkills",
  "Top-level mcpServers hold user-scoped servers; Claude Code owns this file": "backend.configNotes.userMcpServersNote",
  "User settings": "backend.configNotes.userSettings",
  "Project-scoped MCP servers require approval in Claude Code": "backend.configNotes.projectMcpApproval",
  "Shared project settings": "backend.configNotes.sharedProjectSettings",
  "Cursor-only user skills target": "backend.configNotes.cursorOnlyUserSkills",
  "Compatibility discovery root documented by Cursor; may not be read by Codex":
    "backend.configNotes.compatibilityRootMayNotRead",
  "Compatibility discovery root; owned by Claude Code": "backend.configNotes.compatibilityRootOwnedByClaude",
  "Cursor-only project skills target": "backend.configNotes.cursorOnlyProjectSkills",
  "Shared project discovery root also used by Codex": "backend.configNotes.sharedProjectDiscoveryRoot",
  "Compatibility discovery root documented by Cursor": "backend.configNotes.compatibilityRoot",
  "Global Cursor mcp.json": "backend.configNotes.globalCursorMcp",
  "Project Cursor mcp.json": "backend.configNotes.projectCursorMcp",
  "Gemini CLI user settings; top-level mcpServers": "backend.configNotes.geminiUserSettings",
  "Gemini CLI project settings; top-level mcpServers": "backend.configNotes.geminiProjectSettings",
  "OpenCode user config; V2 mcp.servers entries": "backend.configNotes.opencodeUserConfig",
  "OpenCode project config; V2 mcp.servers entries": "backend.configNotes.opencodeProjectConfig",
};

const AGENT_MESSAGE_KEYS: Record<string, string> = {
  "Only Codex configuration was found; the CLI is not on PATH.": "backend.agentMessages.codexConfigOnly",
  "Codex was not detected. Install the CLI or set a custom CLI path.": "backend.agentMessages.codexNotFound",
  "Only Claude Code configuration was found; the CLI is not on PATH.": "backend.agentMessages.claudeConfigOnly",
  "Claude Code was not detected. Install the CLI or set a custom CLI path.": "backend.agentMessages.claudeNotFound",
  "Only Cursor configuration was found; no Cursor app or CLI evidence was detected.":
    "backend.agentMessages.cursorConfigOnly",
  "Cursor was not detected. Install it or set a custom CLI path.": "backend.agentMessages.cursorNotFound",
  "Only Gemini CLI configuration was found; the CLI is not on PATH.":
    "backend.agentMessages.geminiConfigOnly",
  "Gemini CLI was not detected. Install the CLI or set a custom CLI path.":
    "backend.agentMessages.geminiNotFound",
  "Only OpenCode configuration was found; the CLI is not on PATH.":
    "backend.agentMessages.opencodeConfigOnly",
  "OpenCode was not detected. Install the CLI or set a custom CLI path.":
    "backend.agentMessages.opencodeNotFound",
};

export function configNoteLabel(note: string, t: TFunction): string {
  const key = CONFIG_NOTE_KEYS[note];
  return key ? t(key) : note;
}

export function agentMessageLabel(message: string | null | undefined, t: TFunction): string | null {
  if (!message) return null;
  const key = AGENT_MESSAGE_KEYS[message];
  return key ? t(key) : message;
}

export function agentEvidenceLabel(line: string, t: TFunction): string {
  if (line === "CLI 'codex' was not found on PATH") {
    return t("backend.agentEvidence.cliNotFound", { name: "codex" });
  }
  if (line === "CLI 'claude' was not found on PATH") {
    return t("backend.agentEvidence.cliNotFound", { name: "claude" });
  }
  if (line === "No 'cursor-agent' or 'cursor' CLI found on PATH") {
    return t("backend.agentEvidence.cursorCliNotFound");
  }
  if (line === "CLI 'gemini' was not found on PATH") {
    return t("backend.agentEvidence.cliNotFound", { name: "gemini" });
  }
  if (line === "CLI 'opencode' was not found on PATH") {
    return t("backend.agentEvidence.cliNotFound", { name: "opencode" });
  }

  const verified = /^(Source|Config paths) verified (\d{4}-\d{2}-\d{2}): (.+)$/.exec(line);
  if (verified) {
    return verified[1] === "Source"
      ? t("backend.agentEvidence.sourceVerified", { date: verified[2], source: verified[3] })
      : t("backend.agentEvidence.configPathsVerified", { date: verified[2], source: verified[3] });
  }

  const prefix = /^(CLI|Version|Config|Skills|Config dir|User MCP file|Desktop app|Config root|MCP config): (.+)$/.exec(line);
  if (prefix) {
    const keys: Record<string, string> = {
      CLI: "backend.agentEvidence.cliPath",
      Version: "backend.agentEvidence.version",
      Config: "backend.agentEvidence.config",
      Skills: "backend.agentEvidence.skills",
      "Config dir": "backend.agentEvidence.configDir",
      "User MCP file": "backend.agentEvidence.userMcpFile",
      "Desktop app": "backend.agentEvidence.desktopApp",
      "Config root": "backend.agentEvidence.configRoot",
      "MCP config": "backend.agentEvidence.mcpConfig",
    };
    const key = keys[prefix[1] ?? ""];
    return key ? t(key, { value: prefix[2] }) : line;
  }

  return line;
}

export function scopeLabel(scope: string, t: TFunction): string {
  if (!SCOPES.has(scope)) return scope;
  return t(`common.${scope}`);
}

export function configKindLabel(kind: string, t: TFunction): string {
  const key = CONFIG_KIND_KEYS[kind];
  return key ? t(key) : kind;
}

export function sourceLabel(source: string, t: TFunction): string {
  const [kind, ...rest] = source.split(" · ");
  if (!kind) return source;
  const label = SOURCE_KINDS.has(kind) ? t(`skills.sources.${kind}`) : kind;
  return [label, ...rest].join(" · ");
}

export function operationTypeLabel(operationType: string, t: TFunction): string {
  return t(`logs.typeLabels.${operationType}`, { defaultValue: operationType });
}

/**
 * Backend plan/operation summaries are stored as evidence and shared with the
 * CLI. Translate the known generated forms at the presentation boundary; any
 * unrecognised text is returned unchanged rather than guessed at.
 */
export function summaryLabel(summary: string, t: TFunction): string {
  const install = /^Install '(.+)' for (\d+) agents? \((global|project|local)\)$/.exec(summary);
  if (install) {
    return t("planReview.summary.install", {
      name: install[1],
      count: Number(install[2]),
      scope: scopeLabel(install[3] ?? "", t),
    });
  }

  const distribute = /^Distribute '(.+)' from the library to (\d+) agents? \((global|project|local)\)$/.exec(summary);
  if (distribute) {
    return t("planReview.summary.distribute", {
      name: distribute[1],
      count: Number(distribute[2]),
      scope: scopeLabel(distribute[3] ?? "", t),
    });
  }

  const removeSkill = /^Remove '(.+)' from (\d+) managed installations?$/.exec(summary);
  if (removeSkill) {
    return t("planReview.summary.removeSkill", {
      name: removeSkill[1],
      count: Number(removeSkill[2]),
    });
  }

  const configureAdapter =
    /^Configure (Codex|Claude Code|Cursor) MCP server '(.+)' \((global|project|local)\)$/.exec(summary);
  if (configureAdapter) {
    return t("planReview.summary.configureMcpAdapter", {
      agent: configureAdapter[1],
      name: configureAdapter[2],
      scope: scopeLabel(configureAdapter[3] ?? "", t),
    });
  }

  const removeAdapter =
    /^Remove (Codex|Claude Code|Cursor) MCP server '(.+)' \((global|project|local)\)$/.exec(summary);
  if (removeAdapter) {
    return t("planReview.summary.removeMcpAdapter", {
      agent: removeAdapter[1],
      name: removeAdapter[2],
      scope: scopeLabel(removeAdapter[3] ?? "", t),
    });
  }

  const removeAdapterShort = /^Remove (Codex|Claude Code|Cursor) MCP server '(.+)'$/.exec(summary);
  if (removeAdapterShort) {
    return t("planReview.summary.removeMcpAdapterShort", {
      agent: removeAdapterShort[1],
      name: removeAdapterShort[2],
    });
  }

  const configureMcp = /^Configure MCP server '(.+)' for (\d+) agents? \((global|project|local)\)$/.exec(summary);
  if (configureMcp) {
    return t("planReview.summary.configureMcp", {
      name: configureMcp[1],
      count: Number(configureMcp[2]),
      scope: scopeLabel(configureMcp[3] ?? "", t),
    });
  }

  const removeMcp = /^Remove MCP server '(.+)' for (\d+) agents? \((global|project|local)\)$/.exec(summary);
  if (removeMcp) {
    return t("planReview.summary.removeMcp", {
      name: removeMcp[1],
      count: Number(removeMcp[2]),
      scope: scopeLabel(removeMcp[3] ?? "", t),
    });
  }

  const restore = /^Restore backup (.+) \((\d+) files?\)$/.exec(summary);
  if (restore) {
    return t("planReview.summary.restoreBackup", {
      id: restore[1],
      count: Number(restore[2]),
    });
  }

  return summary;
}
