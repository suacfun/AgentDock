import { afterEach, describe, expect, it } from "vitest";
import i18n from "../i18n";
import {
  agentEvidenceLabel,
  agentMessageLabel,
  configKindLabel,
  configNoteLabel,
  scopeLabel,
  sourceLabel,
  summaryLabel,
} from "./localize";

afterEach(async () => {
  await i18n.changeLanguage("zh-CN");
});

describe("localization helpers", () => {
  it("renders generated summaries and enum labels in Chinese", () => {
    const t = i18n.t;
    expect(summaryLabel("Install 'demo' for 1 agent (global)", t)).toBe("安装“demo”到 1 个智能体（全局）");
    expect(summaryLabel("Restore backup abc (2 files)", t)).toBe("恢复备份 abc（2 个文件）");
    expect(sourceLabel("zip", t)).toBe("ZIP 压缩包");
    expect(scopeLabel("project", t)).toBe("项目");
    expect(configKindLabel("settings", t)).toBe("设置");
    expect(configNoteLabel("User settings", t)).toBe("用户设置");
    expect(agentEvidenceLabel("Version: 1.2.3", t)).toBe("版本：1.2.3");
    expect(agentMessageLabel("Cursor was not detected. Install it or set a custom CLI path.", t)).toBe(
      "未检测到 Cursor。请安装 Cursor，或设置自定义 CLI 路径。",
    );
  });

  it("keeps English resources available when the language switches to en", async () => {
    await i18n.changeLanguage("en");
    const t = i18n.t;
    expect(summaryLabel("Install 'demo' for 1 agent (global)", t)).toBe("Install 'demo' for 1 agent(s) (Global)");
    expect(sourceLabel("zip", t)).toBe("ZIP archive");
    expect(scopeLabel("project", t)).toBe("Project");
    expect(configKindLabel("settings", t)).toBe("Settings");
    expect(configNoteLabel("User settings", t)).toBe("User settings");
    expect(agentEvidenceLabel("Version: 1.2.3", t)).toBe("Version: 1.2.3");
  });
});
