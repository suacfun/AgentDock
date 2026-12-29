// Use a release WebView2 process and the native CLI. No agent accounts, real
// profiles or inherited tokens are required. All input files are generated.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import {
  copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync,
} from "node:fs";
import { createServer } from "node:net";
import { join, resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { chromium } from "playwright-core";

if (process.platform !== "win32") throw Error("Requires a Windows desktop with WebView2");
const target = resolve(process.env.CARGO_TARGET_DIR || "target");
const release = join(target, "release");
const cli = join(release, "agentdock.exe");
const desktop = resolve(process.env.AGENTDOCK_UI_BINARY || join(release, "agentdock-desktop.exe"));
const fixture = resolve(process.env.AGENTDOCK_FIXTURE || join(target, "debug", "task_fixture.exe"));
for (const binary of [cli, desktop, fixture]) assert(existsSync(binary), "Build " + binary);

const parent = resolve("target/smoke");
mkdirSync(parent, { recursive: true });
const root = mkdtempSync(join(parent, "win-"));
const subdir = (part) => {
  const dir = join(root, part);
  mkdirSync(dir, { recursive: true });
  return dir;
};
const home = subdir("profile");
const workspace = subdir("验证 workspace");
const bin = subdir("bin");
const skill = subdir("source/check-skill");
const fakeCli = join(bin, "claude.exe");
copyFileSync(fixture, fakeCli);
const windows = process.env.SystemRoot;
const env = {
  SystemRoot: windows, WINDIR: windows, COMSPEC: join(windows, "System32/cmd.exe"),
  PATH: [bin, join(windows, "System32"), windows].join(";"),
  PATHEXT: ".EXE;.COM;.CMD;.BAT",
  HOME: home, USERPROFILE: home,
  APPDATA: subdir("app-data"), LOCALAPPDATA: subdir("local"),
  CODEX_HOME: subdir("profile/.codex"), CLAUDE_CONFIG_DIR: subdir("profile/.claude"),
  AGENTDOCK_HOME: subdir("data"),
  TEMP: subdir("temp"), TMP: subdir("temp"),
  WEBVIEW2_USER_DATA_FOLDER: subdir("webview"),
};
const options = { cwd: workspace, env, windowsHide: true, encoding: "utf8", timeout: 15000 };
const command = (...args) => JSON.parse(execFileSync(cli, ["--json", "skills", ...args], options));
const native = (page, name, args = {}) =>
  page.evaluate(([command, payload]) => window.__TAURI_INTERNALS__.invoke(command, payload), [name, args]);
async function until(fn, message, timeout = 12000) {
  const start = Date.now();
  while (Date.now() - start < timeout) {
    const result = await fn();
    if (result) return result;
    await delay(90);
  }
  throw Error(message);
}

const manifest = "---\nname: check-skill\ndescription: Offline documentation fixture.\nversion: 1.0.0\n---\n# Notes\n";
writeFileSync(join(skill, "SKILL.md"), manifest);
assert.deepEqual(command("check").copies, []);
const plan = command("install", skill, "--agent", "codex", "--dry-run");
assert.equal(plan.length, 1);
assert.equal(plan[0].changes.length, 1);
const install = command("install", skill, "--agent", "codex", "--yes");
assert.equal(install[0].status, "completed");
const clean = command("check").copies;
assert.equal(clean.length, 1);
assert.equal(clean[0].status, "matches");
assert.equal(clean[0].libraryStatus, "matches");
const installed = join(home, ".agents/skills/check-skill");
assert.equal(readFileSync(join(installed, "SKILL.md"), "utf8"), manifest);
writeFileSync(join(installed, "本地 说明.txt"), "Only in the installed copy.");
writeFileSync(join(skill, "SKILL.md"), manifest.replace("1.0.0", "1.1.0"));
const diff = command("check", "--source", skill);
assert.equal(diff.copies[0].status, "modified");
assert.equal(diff.copies[0].candidateChanges.changed, 1);
assert.equal(diff.copies[0].candidateChanges.removed, 1);
assert.equal(diff.copies[0].localChanges.added, 1);
assert.equal(readFileSync(join(installed, "SKILL.md"), "utf8"), manifest);
console.log("PASS  CLI install, receipt, offline diff and unchanged inputs");

async function launch() {
  const listener = createServer();
  listener.listen(0, "127.0.0.1");
  await once(listener, "listening");
  const { port } = listener.address();
  await new Promise((done) => listener.close(done));
  const started = Date.now();
  const proc = spawn(desktop, [], {
    cwd: workspace, stdio: "ignore", windowsHide: true,
    env: {
      ...env,
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:
        "--remote-debugging-port=" + port + " --remote-debugging-address=127.0.0.1",
    },
  });
  const events = [];
  const closeWindow = (kind) => {
    execFileSync("pwsh.exe", [
      "-NoProfile", "-NonInteractive", "-File", resolve("scripts/close-test-window.ps1"),
      "-ProcessId", String(proc.pid), "-StartedAt", String(started), "-Kind", kind,
    ], { windowsHide: true, timeout: 12000, encoding: "utf8" });
  };
  const endpoint = "http://127.0.0.1:" + port;
  console.log("Test WebView", proc.pid, endpoint);
  let browser;
  try {
    await until(async () => {
      if (proc.exitCode !== null) throw Error("Desktop exited " + proc.exitCode);
      return fetch(endpoint + "/json/version", { signal: AbortSignal.timeout(1000) })
        .then((r) => r.ok).catch(() => false);
    }, "WebView2 did not publish its local target", 22000);
    browser = await chromium.connectOverCDP(endpoint, { timeout: 12000 });
    const page = await until(() => browser.contexts().flatMap((context) => context.pages())
      .find((p) => p.url() !== "about:blank"), "No page in WebView2");
    console.log("QA origin", new URL(page.url()).origin);
    assert(["http://tauri.localhost", "https://tauri.localhost"].includes(new URL(page.url()).origin));
    assert(page, "AgentDock WebView2 page");
    page.setDefaultTimeout(10000);
    page.on("pageerror", (error) => events.push(error.message));
    await page.locator(".sidebar").waitFor();
    const agents = await native(page, "task_agents");
    const available = agents.filter((a) => a.available);
    assert.equal(available.length, 1);
    assert.equal(available[0].cliPath.toLowerCase(), fakeCli.toLowerCase());
    return {
      page, closeWindow,
      async stop() {
        try {
          closeWindow("app");
          await until(() => proc.exitCode !== null, "Window close did not stop AgentDock", 8000);
          assert.equal(proc.exitCode, 0);
          assert.deepEqual(events, []);
        } finally {
          await browser.close().catch(() => {});
          if (proc.exitCode === null) proc.kill();
        }
      },
    };
  } catch (error) {
    await browser?.close().catch(() => {});
    if (proc.exitCode === null) proc.kill();
    throw error;
  }
}

const click = async (page, name) => page.getByRole("button", { name, exact: true }).click();
async function navigate(page, route) {
  await page.locator('.sidebar a[href="#/' + route + '"]').click();
  await page.waitForURL("**/#/" + route);
  await page.locator("main h1").first().waitFor();
}
const snap = (page, name) => page.screenshot({ path: join(root, name + ".png"), scale: "css" });

async function setSettings(page, language, theme) {
  await navigate(page, "settings");
  const form = page.locator("main form");
  await form.locator("#settings-workspace").fill(workspace);
  await form.locator("#settings-language").selectOption(language);
  await form.locator("#settings-theme").selectOption(theme);
  await form.locator('button[type="submit"]').click();
  await until(async () => {
    const settings = await native(page, "settings_get");
    return settings.workspace?.endsWith(workspace) && settings.theme === theme && settings.language === language;
  }, "Settings did not persist");
  await page.locator('html[lang="' + language + '"][data-theme="' + theme + '"]').waitFor();
}

async function checkLayout(page, name) {
  for (const route of ["tasks", "settings", "updates", "skills", "mcp", "agents", "configurations",
    "discover", "security", "diagnostics", "backups", "logs", "about"]) {
    await navigate(page, route);
    await page.locator("main .loading-block").last().waitFor({ state: "hidden" });
    await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
    const overflow = await page.evaluate(() =>
      [...document.querySelectorAll("body, .topbar, .sidebar, .content-scroll, .statusbar")]
        .filter((el) => el.scrollWidth > el.clientWidth + 1).map((el) => el.className || el.tagName));
    assert.deepEqual(overflow, [], "Shell overflow " + route + " " + name + " " + overflow);
  }
  console.log("PASS  13 routes", name);
}

async function checkRelease() {
  const { page, closeWindow, stop } = await launch();
  let treeStarted = false;
  try {
    await setSettings(page, "zh-CN", "dark");
    await navigate(page, "updates");
    await click(page, "检查副本");
    await page.getByText("有改动", { exact: true }).waitFor();
    await page.locator("#copy-folder").fill(skill);
    await click(page, "选择本地候选目录");
    closeWindow("dialog");
    await until(() => page.getByRole("button", { name: "选择本地候选目录" }).isEnabled(), "Picker did not close");
    assert.equal(await page.locator("#copy-folder").inputValue(), skill);
    await click(page, "对比目录");
    await page.getByRole("button", { name: /详情 check-skill codex/ }).click();
    await page.getByText("SKILL.md", { exact: true }).waitFor();
    await page.getByText("本地 说明.txt", { exact: true }).first().waitFor();
    await snap(page, "comparison");
    console.log("PASS  native folder picker cancel, local candidate comparison and file-level details");

    await navigate(page, "tasks");
    await page.locator("#tasks-goal").fill("检查本地示例工作区");
    assert.equal(await page.locator("#tasks-permission").inputValue(), "readOnly");
    await page.locator("#tasks-time-limit").selectOption("300");
    for (const [title, prompt] of [["分析", "FIXTURE_SLEEP"], ["复核", "FIXTURE_OUTPUT"]]) {
      await click(page, "添加任务");
      await page.locator('input[id$="-title"]').last().fill(title);
      await page.locator('textarea[id$="-prompt"]').last().fill(prompt);
    }
    await page.locator("#tasks-permission").selectOption("workspaceWrite");
    await click(page, "并发执行");
    await page.getByRole("dialog").waitFor();
    await page.keyboard.press("Escape");
    await page.getByRole("dialog").waitFor({ state: "hidden" });
    assert.equal((await native(page, "task_runs")).length, 0);
    await page.locator("#tasks-permission").selectOption("readOnly");
    await click(page, "并发执行");
    await page.getByText("fixture waiting", { exact: true }).waitFor();
    const run = (await native(page, "task_runs"))[0];
    assert.equal(run.taskCount, 2);
    assert.equal(run.tasks, undefined);
    await click(page, "停止「分析」");
    const done = await until(async () => {
      const runState = await native(page, "task_run", { runId: run.id });
      return runState.status !== "running" && runState;
    }, "Task cancellation");
    assert.equal(done.timeoutSecs, 300);
    assert.deepEqual(done.tasks.map((task) => task.status), ["cancelled", "completed"]);
    assert.equal(done.tasks[1].outputTruncated, true);
    assert(!JSON.stringify(done).includes("test-do-not-display"));
    await page.getByRole("button", { name: "停止整组" }).waitFor({ state: "hidden" });
    await snap(page, "tasks");
    await click(page, "清除已结束记录");
    await page.getByRole("dialog").getByRole("button", { name: "清除已结束记录" }).click();
    await page.getByText("还没有运行记录。", { exact: true }).waitFor();
    assert.deepEqual(await native(page, "task_runs"), []);
    console.log("PASS  write confirmation, timeout setting, task cancel, large output and history clearing");

    await page.locator('textarea[id$="-prompt"]').last().fill("FIXTURE_SLEEP");
    await click(page, "并发执行");
    await click(page, "停止整组");
    await page.getByRole("dialog").getByRole("button", { name: "停止整组" }).click();
    await until(async () => (await native(page, "task_runs"))[0]?.status === "cancelled", "Run cancellation");
    console.log("PASS  run cancellation");

    const cdp = await page.context().newCDPSession(page);
    await cdp.send("Emulation.setDeviceMetricsOverride", {
      width: 960, height: 640, deviceScaleFactor: 1.25, mobile: false,
    });
    await checkLayout(page, "zh-CN dark 960x640 @1.25");
    await setSettings(page, "en", "light");
    await checkLayout(page, "en light 960x640 @1.25");
    await cdp.send("Emulation.clearDeviceMetricsOverride");
    await navigate(page, "tasks");
    await page.getByRole("heading", { name: "Multi-agent tasks" }).waitFor();

    const { workspace: saved } = await native(page, "settings_get");
    const request = {
      workspace: saved, permissionMode: "workspaceWrite", goal: "test exit",
      tasks: [{ title: "Process tree", domain: "testing", agentId: "claude-code", prompt: "FIXTURE_TREE" }],
    };
    await assert.rejects(native(page, "task_start", { request, writeConfirmed: false }));
    await assert.rejects(native(page, "task_start", {
      request: { ...request, permissionMode: "readOnly", workspace: home },
    }));
    await native(page, "task_start", { request: { ...request, permissionMode: "readOnly" } });
    await until(() => existsSync(join(workspace, "child.started")), "Child did not start");
    treeStarted = true;
  } catch (error) {
    await snap(page, "error").catch(() => {});
    throw error;
  } finally {
    await stop();
  }
  assert(treeStarted);
  await delay(1800);
  assert(!existsSync(join(workspace, "child.escaped")), "CLI child survived application exit");
  console.log("PASS  IPC write and workspace guards, child cleanup on application close");
}

console.log("Isolated artifacts", root);
await checkRelease();
const next = await launch();
try {
  await navigate(next.page, "tasks");
  await next.page.getByRole("heading", { name: "Multi-agent tasks" }).waitFor();
  assert.equal(await next.page.locator("html").getAttribute("data-theme"), "light");
  assert.deepEqual(await native(next.page, "task_runs"), []);
  assert((await native(next.page, "settings_get")).workspace.endsWith(workspace));
  console.log("PASS  restart preserved settings and cleared session history");
} finally {
  await next.stop();
}
