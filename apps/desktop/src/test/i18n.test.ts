import { readFileSync, readdirSync, statSync } from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import en from "../locales/en";
import zhCN from "../locales/zh-CN";

function flatten(value: unknown, prefix = "", result = new Set<string>()): Set<string> {
  if (typeof value !== "object" || value === null) {
    result.add(prefix);
    return result;
  }
  for (const [key, child] of Object.entries(value as Record<string, unknown>)) {
    flatten(child, prefix ? `${prefix}.${key}` : key, result);
  }
  return result;
}

function sourceFiles(directory: string): string[] {
  const found: string[] = [];
  for (const entry of readdirSync(directory)) {
    const full = path.join(directory, entry);
    const stats = statSync(full);
    if (stats.isDirectory()) {
      if (["locales", "test"].includes(entry)) continue;
      found.push(...sourceFiles(full));
    } else if (/\.(ts|tsx)$/.test(entry) && !entry.endsWith(".test.ts") && !entry.endsWith(".test.tsx")) {
      found.push(full);
    }
  }
  return found;
}

describe("i18n resources", () => {
  it("keeps distinct English and Simplified Chinese labels for the same navigation keys", () => {
    expect(en.nav.overview).toBe("Overview");
    expect(zhCN.nav.overview).toBe("总览");
    expect(en.nav.agents).toBe("Agents");
    expect(zhCN.nav.agents).toBe("智能体");
    expect(en.nav.skills).toBe("Skills");
    expect(zhCN.nav.skills).toBe("技能");
  });

  it("covers every dynamic task and run status in both languages", () => {
    for (const locale of [en, zhCN]) {
      expect(Object.keys(locale.tasks.runStatus).sort()).toEqual(["cancelled", "completed", "failed", "running"]);
      expect(Object.keys(locale.tasks.taskStatus).sort()).toEqual([
        "cancelled", "cancelling", "completed", "failed", "pending", "running", "timedOut",
      ]);
    }
  });

  it("contains every static translation key used by the UI in both languages", () => {
    const enKeys = flatten(en);
    const zhKeys = flatten(zhCN);
    const missing: string[] = [];
    const srcRoot = path.resolve(__dirname, "..");
    for (const file of sourceFiles(srcRoot)) {
      const text = readFileSync(file, "utf8");
      const pattern = /\bt\(\s*["`']([A-Za-z0-9_.-]+)["`']/g;
      for (const match of text.matchAll(pattern)) {
        const key = match[1];
        if (!key) continue;
        if (!enKeys.has(key)) missing.push(`en:${key} (${path.relative(srcRoot, file)})`);
        if (!zhKeys.has(key)) missing.push(`zh-CN:${key} (${path.relative(srcRoot, file)})`);
      }
    }
    expect(missing).toEqual([]);
  });
});
